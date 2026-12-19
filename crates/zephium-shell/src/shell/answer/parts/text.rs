//! A paragraph with a name.

use gpui::prelude::FluentBuilder as _;
use zephium_ui::tokens::{radius, space, text as step};

use super::*;

/// How wide the name of a point is.
const NAME: f32 = 132.;

impl AnswerLayer {
    pub(super) fn text(
        &self,
        id: u16,
        title: &SharedString,
        text: &SharedString,
        sources: &[Cite],
        sight: &Sight,
    ) -> Drawn {
        let (s, ink) = (sight.scale, sight.look.ink.secondary);
        let new = sight.look.marked;
        let new = new.opacity(new.a * self.fresh(id, 0));
        if let Some((first, rows)) = topics(text) {
            let says = |words: &str| look::words(words.to_owned(), step::reading(), 24, ink, s);
            let bare = rows.iter().all(|(name, _)| name.is_empty());
            let rows = rows.into_iter().map(|(name, said)| {
                let name =
                    look::words(name.to_owned(), step::title(), 2, sight.look.ink.primary, s);
                div()
                    .flex()
                    .items_start()
                    .gap(s.of(space::s16()))
                    .when(!bare, |el| el.child(name.flex_none().w(s.at(NAME))))
                    .child(says(said).flex_1().min_w_0())
            });
            let body = div()
                .flex()
                .flex_col()
                .gap(s.of(space::s12()))
                .when(!first.is_empty(), |el| el.child(says(first)))
                .children(rows);
            return Drawn::new(title.clone(), body).from(sources.to_vec());
        }
        let words = look::words(text.clone(), step::reading(), 24, ink, s)
            .rounded(s.of(radius::mark()))
            .mx(-s.of(space::s4()))
            .px(s.of(space::s4()))
            .bg(new);
        Drawn::new(title.clone(), words).from(sources.to_vec())
    }
}

/// Words that go through one thing after another, each with its name before
/// a colon: what comes first, then each name with what is said of it.
///
/// Points with a mark of their own need no name.
fn topics(text: &str) -> Option<(&str, Vec<(&str, &str)>)> {
    const MARK: char = '\u{2022}';
    /// A name is no longer than this, and fewer of them are just sentences.
    const NAME: usize = 32;
    const LEAST: usize = 3;
    let named = |point: &'_ str| -> Option<usize> {
        let (name, _) = point.split_once(": ")?;
        let plain = !name.contains(['.', ',', ';', '?', '!', '\n', '\u{201c}', '"']);
        let short = name.chars().count() <= NAME;
        (plain && short && name.starts_with(char::is_uppercase)).then_some(name.len())
    };
    if text.matches(MARK).count() >= LEAST {
        let (first, points) = text.split_once(MARK)?;
        let points = points.split(MARK).map(str::trim).filter(|p| !p.is_empty());
        let rows = points.map(|point| match named(point) {
            Some(end) => (&point[..end], point[end + 1..].trim()),
            None => ("", point),
        });
        return Some((first.trim(), rows.collect()));
    }
    let starts = std::iter::once(0).chain(
        text.match_indices(['.', '?', '!', '\n'])
            .filter(|(i, c)| *c == "\n" || text[i + 1..].starts_with([' ', '\n']))
            .map(|(i, _)| i + 1),
    );
    let mut names = Vec::new();
    for start in starts {
        let rest = text[start..].trim_start();
        let at = text.len() - rest.len();
        if let Some(end) = named(rest) {
            names.push((at, &rest[..end], at + end + 1));
        }
    }
    if names.len() < LEAST {
        return None;
    }
    let ends = names.iter().skip(1).map(|n| n.0).chain([text.len()]);
    let rows = names.iter().zip(ends);
    let rows = rows.map(|((_, name, from), to)| (*name, text[*from..to].trim()));
    Some((text[..names[0].0].trim(), rows.collect()))
}

#[cfg(test)]
mod tests {
    use super::topics;

    #[test]
    fn named_points_stand_one_under_another() {
        let words = "I would take Bose. Noise: both are good. Comfort and size: \
            Bose folds; Sony does not. Sound: Sony is leaner.";
        let (first, rows) = topics(words).unwrap();
        assert_eq!(first, "I would take Bose.");
        assert_eq!(rows[1], ("Comfort and size", "Bose folds; Sony does not."));
        assert_eq!(rows.len(), 3);
        let words = "Both are good. \u{2022} Sound: Sony is leaner. \
            \u{2022} Both have cables. \u{2022} Value: prices differ.";
        let (first, rows) = topics(words).unwrap();
        assert_eq!(first, "Both are good.");
        assert_eq!(rows[0], ("Sound", "Sony is leaner."));
        assert_eq!(rows[1], ("", "Both have cables."));
        assert!(topics("It opens at 9: be early. Bring water. Note: no cash.").is_none());
    }
}
