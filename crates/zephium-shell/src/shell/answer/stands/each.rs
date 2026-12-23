//! Things to choose from that are told and not measured: each stands there as
//! itself, under a photograph of it, with what speaks for it and what against.

use zephium_host::cards::runs::{Place, Thing, Words};
use zephium_ui::parts::answer::{Each, EachTold, Held, Room};
use zephium_ui::parts::found::{Pane, Still};
use zephium_ui::tokens::radius;

use super::super::pictures::Shot;
use super::choice::named;
use super::*;

/// So many pages are asked for a photograph of a thing.
const SHOTS: usize = 3;
/// A photograph that has another row below it.
const LOW: f32 = 128.;

/// The words of a name or a title.
fn letters(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words = words.filter(|w| w.chars().count() > 2);
    words.map(str::to_lowercase).collect()
}

/// The word that is only in the name of each.
fn names_of(things: &[Thing]) -> Option<Vec<String>> {
    let all: Vec<_> = things.iter().map(|t| letters(&t.name)).collect();
    let own = all.iter().enumerate().map(|(i, words)| {
        let others = |w: &String| (all.iter().enumerate()).any(|(k, o)| k != i && o.contains(w));
        words.iter().find(|w| !others(w)).cloned()
    });
    own.collect()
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
        let Some(shots) = self.shots_of(things, on, cx) else {
            return vec![];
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

    /// The photographs of pages that are about one of them alone.
    fn shots_of(&mut self, things: &[Thing], on: On, cx: &mut Context<Self>) -> Option<Vec<Still>> {
        let own = names_of(things)?;
        let mut pages: Vec<Vec<String>> = vec![vec![]; things.len()];
        for source in on.doc.sources.iter().filter(|s| !s.entered) {
            let Some(url) = source.url.as_ref() else {
                continue;
            };
            let title = letters(&source.title);
            let mut about = own.iter().enumerate().filter(|(_, n)| title.contains(*n));
            if let (Some((i, _)), None) = (about.next(), about.next())
                && pages[i].len() < SHOTS
                && !pages[i].iter().any(|p| **p == **url)
            {
                pages[i].push(url.to_string());
            }
        }
        if pages.iter().any(Vec::is_empty) {
            return None;
        }
        let mut waits = false;
        let mut shots = Vec::with_capacity(things.len());
        let mut seen = Vec::with_capacity(things.len());
        for pages in pages {
            let mut found = None;
            for url in &pages {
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
                None => return None,
            }
        }
        (!waits).then_some(shots)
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
        let most = if across < things.len() { LOW } else { f32::MAX };
        let photos = self.photos_of(things, (table, &room, most), on, cx);
        let mut photos = photos.into_iter();
        let mut told = Vec::with_capacity(things.len());
        for (i, thing) in things.iter().enumerate() {
            let choice = (pick == Some(i)).then(|| match chosen {
                true => "Your pick".into(),
                false => "My choice".into(),
            });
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
                    .map(|_| self.value(thing, (table, at, i), (step, ink), on, cx))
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
            all,
            across,
            room,
            step,
            scale: s,
        }
        .into_any_element()
    }
}
