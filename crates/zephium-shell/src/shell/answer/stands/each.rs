//! Things to choose from that are told and not measured: each stands there as
//! itself, under a photograph of it, with what speaks for it and what against.

use zephium_host::cards::runs::{Place, Thing, Words};
use zephium_ui::parts::answer::{Each, EachTold, Held, Room};
use zephium_ui::parts::found::{Pane, Still};
use zephium_ui::tokens::{radius, size};

use super::super::pictures::Shot;
use super::choice::{chosen_by, named};
use super::*;

/// So many pages are asked for a photograph of a thing.
const SHOTS: usize = 3;
/// How high a photograph is to its width where another row stands below. Any
/// lower, and it would no longer fill its place.
const LOW: f32 = 0.5;
/// A reason is about this many letters long, before it is written.
const REASON: f32 = 75.;

/// The words of a name or a title. A short one says something only with a
/// figure in it, such as S8.
fn letters(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    let tells = |w: &&str| w.chars().count() > 2 || w.contains(|c: char| c.is_ascii_digit());
    words.filter(tells).map(str::to_lowercase).collect()
}

/// Which of these things a title is about alone, and how much of its name it
/// says. Another number is another thing: the C20 is not the C10.
fn about(title: &str, names: &[Vec<String>]) -> Option<(usize, usize)> {
    let title = letters(title);
    let own = |i: usize, word: &String| {
        let mut others = names.iter().enumerate().filter(|(k, _)| *k != i);
        !others.any(|(_, name)| name.contains(word))
    };
    let mut named = names.iter().enumerate().filter(|(i, name)| {
        let mut words = name.iter().filter(|word| own(*i, word));
        words.any(|word| title.contains(word))
    });
    let (Some((at, name)), None) = (named.next(), named.next()) else {
        return None;
    };
    let mut numbers = (name.iter()).filter(|w| w.contains(|c: char| c.is_ascii_digit()));
    let said = name.iter().filter(|word| title.contains(word)).count();
    numbers
        .all(|word| title.contains(word))
        .then_some((at, said))
}

/// The photographs there are of several things.
enum Shots {
    None,
    /// Not all of them are here yet.
    Wait,
    All(Vec<Still>),
}

impl AnswerLayer {
    /// A photograph over the name of each of them, or of none: a gap would say
    /// that something is missing.
    pub(super) fn photos_of(
        &mut self,
        things: &[Thing],
        (table, room, most): (u16, &Room, f32),
        on: On,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let shots = match self.shots_of(things, on, cx) {
            Shots::All(shots) => shots,
            // Their room is there before they are, so that nothing moves.
            Shots::Wait if on.open() => things.iter().map(|_| Still::Coming).collect(),
            Shots::Wait | Shots::None => return vec![],
        };
        let s = on.sight.scale;
        let high = Held::shot(room).min(most) * self.came(("photos", table));
        let photo = |still| {
            div().h(s.at(high)).child(Pane {
                still,
                corner: radius::row(),
                scale: s,
            })
        };
        shots.into_iter().map(photo).collect()
    }

    /// The photographs of the pages that are each thing's own, or are about it
    /// alone, first of those that say most of its name. The same thing in two
    /// shops is one thing.
    fn shots_of(&mut self, things: &[Thing], on: On, cx: &mut Context<Self>) -> Shots {
        let bare = |t: &Thing| letters(t.name.split(", at ").next().unwrap_or(&t.name));
        let mut names: Vec<Vec<String>> = Vec::new();
        let mut which = Vec::with_capacity(things.len());
        for name in things.iter().map(bare) {
            let at = names.iter().position(|n| *n == name).unwrap_or(names.len());
            if at == names.len() {
                names.push(name);
            }
            which.push(at);
        }
        let mut pages: Vec<Vec<(usize, String)>> = vec![vec![]; names.len()];
        let own = |n: Cite| things.iter().position(|t| t.own && t.page == Some(n));
        for (n, source) in (1..).zip(&on.doc.sources) {
            let Some(url) = source.url.as_ref().filter(|_| !source.entered) else {
                continue;
            };
            let own = own(n).map(|i| (which[i], usize::MAX));
            if let Some((i, said)) = own.or_else(|| about(&source.title, &names))
                && !pages[i].iter().any(|(_, p)| **p == **url)
            {
                pages[i].push((said, url.to_string()));
            }
        }
        if pages.iter().any(Vec::is_empty) {
            return Shots::None;
        }
        for pages in &mut pages {
            pages.sort_by_key(|(said, _)| std::cmp::Reverse(*said));
            pages.truncate(SHOTS);
        }
        let mut waits = false;
        let mut shots = Vec::with_capacity(names.len());
        let mut seen = Vec::with_capacity(names.len());
        for pages in pages {
            let mut found = None;
            for (_, url) in &pages {
                match self.shot_of(url, cx) {
                    Shot::Photo(_, which) if seen.contains(&which) => continue,
                    Shot::Photo(still, which) => {
                        seen.push(which);
                        found = Some(still);
                    }
                    Shot::Waits => waits = true,
                    Shot::None => continue,
                }
                break;
            }
            match found {
                Some(still) => shots.push(still),
                None if waits => {}
                None => return Shots::None,
            }
        }
        match waits {
            true => Shots::Wait,
            false => Shots::All(which.into_iter().map(|i| shots[i].clone()).collect()),
        }
    }

    pub(super) fn each(
        &mut self,
        things: &[Thing],
        (pick, chosen): (Option<usize>, bool),
        (table, all): (u16, &Words),
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (s, look) = (on.sight.scale, on.sight.look);
        let across = Each::across(on.width, things.len());
        let room = Each::room(on.width, across);
        let step = match room.is_close() {
            true => text::body(),
            false => text::reading(),
        };
        // In several rows the words of each are to be seen with it.
        let most = match across < things.len() {
            true => room.each * LOW,
            false => f32::MAX,
        };
        let wide = room.each - f32::from(size::icon_s() + space::s8());
        let letters = wide / (f32::from(step.size) * 0.5);
        let rows = ((REASON / letters).ceil() as usize).clamp(1, 3);
        // They keep that room until all are written, and what they don't need
        // of it goes as the choice comes.
        let kept = rows as f32 * f32::from(step.line) * (1. - self.taken(table, on));
        let photos = self.photos_of(things, (table, &room, most), on, cx);
        let mut photos = photos.into_iter();
        let mut told = Vec::with_capacity(things.len());
        for (i, thing) in things.iter().enumerate() {
            let choice = chosen_by(pick == Some(i), chosen, on.open());
            let head = div()
                .flex()
                .flex_col()
                .gap(s.of(space::s12()))
                .children(photos.next())
                .child(Held::head(
                    named(&thing.name),
                    None,
                    choice,
                    &room,
                    &look,
                    s,
                ));
            let mut reason = |at: usize, ink| {
                let place = thing.places.get(at).map(|(_, place)| place);
                place
                    .filter(|place| !matches!(place, Place::Empty))
                    .map(|_| {
                        let said = self.value(thing, (table, at, i), (step, ink), on, cx);
                        div().min_h(s.at(kept)).child(said).into_any_element()
                    })
            };
            let (good, bad) = (reason(0, look.ink.primary), reason(1, look.ink.secondary));
            told.push(EachTold {
                head: self.thing(i, &Self::one(thing), head.into_any_element(), on, cx),
                good,
                bad,
            });
        }
        let all = (!all.is_empty()).then(|| {
            let drawn = Prose {
                id: "of-all".into(),
                runs: self.runs(on.doc, all, on.sight),
                step: text::reading(),
                ink: look.ink.secondary,
                lines: None,
                trace: on.trace.clone(),
                open: self.follows(cx),
                scale: s,
            };
            let wide = on.width.min(super::super::written::MEASURE);
            div().max_w(s.at(wide)).child(drawn).into_any_element()
        });
        Each {
            things: told,
            pick: self.pick_now(pick, table),
            taken: self.taken(table, on),
            all,
            across,
            room,
            step,
            scale: s,
        }
        .into_any_element()
    }
}

#[test]
fn a_photograph_is_of_the_very_thing() {
    let names = ["Roborock Saros 10R", "Eufy C10 (with station)"].map(letters);
    let of = |title| about(title, &names);
    assert_eq!(of("Robot sprzątający ROBOROCK Saros 10R"), Some((0, 3)));
    assert_eq!(of("Saros 10R"), Some((0, 2)));
    assert_eq!(of("Roborock Q Revo in the test"), None);
    assert_eq!(of("Eufy C20"), None);
    assert_eq!(of("Roborock Saros 10R or Eufy C10?"), None);
    let places = ["Valencia", "Las Palmas"].map(letters);
    assert_eq!(about("A week in Valencia", &places), Some((0, 1)));
}
