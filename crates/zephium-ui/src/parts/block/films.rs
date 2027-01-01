//! Something to watch: the best of it large, and what else there is beside
//! it. One goes there by pressing any of them.

use super::*;
use crate::parts::found::{fit_line, ClipCard, Filmed};
use crate::tokens::text::{body, heading, label, small};
use gpui::{IntoElement, RenderOnce};

#[derive(Clone)]
pub struct Film {
    pub title: SharedString,
    /// Who made it, and when.
    pub by: Vec<SharedString>,
    pub length: SharedString,
    pub picture: Still,
}

#[derive(Clone, IntoElement)]
pub struct Films {
    pub name: SharedString,
    pub all: Vec<Film>,
    pub does: Option<Does>,
    pub scale: Scale,
}

const FIRST: f32 = 432.;
const BESIDE: f32 = 28.;
const SMALL: f32 = 132.;
const GAP: f32 = 12.;
const WORDS: f32 = 172.;
/// From one of the others to the next.
const ROWS: f32 = 18.;
const UNDER: f32 = 12.;

impl Films {
    pub fn wide(&self) -> f32 {
        match self.all.len() {
            0 | 1 => FIRST,
            _ => FIRST + BESIDE + SMALL + GAP + WORDS,
        }
    }

    fn lead(&self, cx: &App) -> f32 {
        let title = self
            .all
            .first()
            .map_or("".into(), |film| film.title.clone());
        let title = lines(&title, heading(), FIRST, 2, cx).max(1);
        ClipCard::still_high(FIRST) + UNDER + high(heading(), title) + 2. + high(body(), 1)
    }

    pub fn height(&self, cx: &App) -> f32 {
        let others = self.all.len().saturating_sub(1) as f32;
        let others = others * (ClipCard::still_high(SMALL) + ROWS) - ROWS;
        name_high(&self.name) + self.lead(cx).max(others)
    }
}

impl RenderOnce for Films {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let does = self.does.clone();
        let by = |film: &Film, step, wide| {
            let by: Vec<&str> = film.by.iter().map(AsRef::as_ref).collect();
            say(fit_line(&by, step, wide, cx), step, 1, look.ink.tertiary, s)
        };
        let still = |film: &Film, wide, near| {
            let filmed = Filmed {
                picture: film.picture.clone(),
                length: film.length.clone(),
                icon: None,
                wide,
                near,
                scale: s,
            };
            filmed.draw(&look)
        };
        let press = |n: usize, film: &Film, el| {
            let name = match film.length.is_empty() {
                true => film.title.clone(),
                false => format!("{}, {}", film.title, film.length).into(),
            };
            pressed(("film", n), name, el, Deed::Open(n), &does, &look)
        };
        let mut all = self.all.iter().enumerate();
        let first = all.next().map(|(n, film)| {
            let title = fit(&film.title, heading(), FIRST, 2, cx);
            let high = lines(&title, heading(), FIRST, 2, cx).max(1);
            let el = div()
                .w(s.at(FIRST))
                .flex_none()
                .rounded(s.of(radius::card()))
                .child(still(film, FIRST, true))
                .child(say(title, heading(), high, look.ink.primary, s).mt(s.at(UNDER)))
                .child(by(film, body(), FIRST).mt(s.at(2.)));
            press(n, film, el)
        });
        let others = all.map(|(n, film)| {
            let title = fit(&film.title, label(), WORDS, 2, cx);
            let high = lines(&title, label(), WORDS, 2, cx).max(1);
            let words = div()
                .w(s.at(WORDS))
                .child(say(title, label(), high, look.ink.primary, s))
                .child(by(film, small(), WORDS).mt(s.at(2.)));
            let el = div()
                .flex()
                .items_center()
                .gap(s.at(GAP))
                .rounded(s.of(radius::card()))
                .child(still(film, SMALL, false))
                .child(words);
            press(n, film, el)
        });
        let others: Vec<_> = others.collect();
        div()
            .w(s.at(self.wide()))
            .children(name_of(&self.name, &look, s))
            .child(
                div()
                    .flex()
                    .gap(s.at(BESIDE))
                    .children(first)
                    .child(div().flex().flex_col().gap(s.at(ROWS)).children(others)),
            )
    }
}
