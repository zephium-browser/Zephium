//! Something to watch: the best of it large, and what else there is beside
//! it. One goes there by pressing any of them.

use super::*;
use crate::parts::found::{fit_line, ClipCard, Filmed};
use crate::tokens::text::{body, heading, label, small, title};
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
    /// The others stand under the first and not beside it, as where it goes
    /// along something that is read.
    pub tall: bool,
    pub does: Option<Does>,
    pub scale: Scale,
}

const FIRST: f32 = 432.;
/// The same where the others stand under it.
const TALL: f32 = 336.;
const BESIDE: f32 = 28.;
const SMALL: f32 = 132.;
const GAP: f32 = 12.;
const WORDS: f32 = 172.;
/// From one of the others to the next.
const ROWS: f32 = 18.;
const UNDER: f32 = 12.;

impl Films {
    fn first(&self) -> (f32, Step) {
        match self.tall {
            true => (TALL, title()),
            false => (FIRST, heading()),
        }
    }

    pub fn wide(&self) -> f32 {
        match self.all.len() {
            _ if self.tall => TALL,
            0 | 1 => FIRST,
            _ => FIRST + BESIDE + SMALL + GAP + WORDS,
        }
    }

    fn lead(&self, cx: &App) -> f32 {
        let name = self
            .all
            .first()
            .map_or("".into(), |film| film.title.clone());
        let (wide, step) = self.first();
        let name = lines(&name, step, wide, 2, cx).max(1);
        ClipCard::still_high(wide) + UNDER + high(step, name) + 2. + high(body(), 1)
    }

    pub fn height(&self, cx: &App) -> f32 {
        let others = self.all.len().saturating_sub(1) as f32;
        let others = others * (ClipCard::still_high(SMALL) + ROWS) - ROWS;
        let lead = self.lead(cx);
        name_high(&self.name)
            + match self.tall {
                true if others > 0. => lead + BESIDE + others,
                _ => lead.max(others),
            }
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
        let (wide, step) = self.first();
        let first = all.next().map(|(n, film)| {
            let title = fit(&film.title, step, wide, 2, cx);
            let high = lines(&title, step, wide, 2, cx).max(1);
            let el = div()
                .w(s.at(wide))
                .flex_none()
                .rounded(s.of(radius::card()))
                .child(still(film, wide, true))
                .child(say(title, step, high, look.ink.primary, s).mt(s.at(UNDER)))
                .child(by(film, body(), wide).mt(s.at(2.)));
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
                    .when(self.tall, Styled::flex_col)
                    .gap(s.at(BESIDE))
                    .children(first)
                    .child(div().flex().flex_col().gap(s.at(ROWS)).children(others)),
            )
    }
}
