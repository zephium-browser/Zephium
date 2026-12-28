//! An answer that is written anew because they replied to it. It stays where
//! it is, and only what says something else now comes in again.

use super::*;

#[derive(Default)]
pub(in crate::shell::answer) struct Renewed {
    /// They replied, or it takes another one now: from here on what changes
    /// is new to them.
    on: bool,
    /// What each place says, and since when, where that is not what it said.
    said: HashMap<u64, (u64, Option<Instant>)>,
    /// What stands in it besides its head and its values.
    body: u64,
}

impl Renewed {
    pub(in crate::shell::answer) fn turn(&mut self, view: &AnswerView) {
        let turned = view.stands.as_ref().is_some_and(|l| l.turned.is_some());
        self.on |= view.said.is_some() || turned;
        if self.on {
            let words = view.blocks.iter().map(|b| match &b.part {
                Part::Written(section) => format!("{section:?}"),
                _ => String::new(),
            });
            self.body = key(words.collect::<Vec<_>>());
        }
    }

    pub(in crate::shell::answer) fn moves(&self) -> bool {
        let since = self.said.values().filter_map(|(_, at)| *at);
        since.into_iter().any(|at| at.elapsed() < motion::open())
    }

    /// How far what stands in a place has come since it says that.
    pub(super) fn part(&mut self, place: impl Hash, says: impl Hash) -> f32 {
        let (says, since) = (key(says), self.on.then(Instant::now));
        let (was, at) = self.said.entry(key(place)).or_insert((says, since));
        if *was != says {
            (*was, *at) = (says, since);
        }
        at.map_or(1., eased)
    }

    /// The same for a place that got its value while the answer was open.
    pub(super) fn filled(&mut self, place: impl Hash, says: impl Hash) -> f32 {
        let on = std::mem::replace(&mut self.on, true);
        let place = key(place);
        let new = !self.said.contains_key(&key(place));
        let part = self.part(place, says);
        self.on = on;
        if new && !on {
            self.said.entry(key(place)).and_modify(|(_, at)| *at = None);
            return 1.;
        }
        part
    }

    pub(super) fn body(&mut self, place: &str) -> f32 {
        let body = self.body;
        self.part(place, body)
    }
}

#[test]
fn a_value_comes_in_when_it_takes_an_empty_place() {
    let mut renewed = Renewed::default();
    // What was there from the first moment only stands there.
    assert_eq!(renewed.filled("price", "9 zł"), 1.);
    assert_eq!(renewed.filled("weight", ""), 1.);
    assert!(!renewed.moves());
    assert!(renewed.filled("weight", "3 kg") < 1.);
    assert!(renewed.moves());
}
